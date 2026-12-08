//! `objects.bsobj` (the game-data tools' `bsr-objpack`): `BSOBJ\0\0\0`, version u32, header length
//! u32, the JSON header, zero padding to 16 bytes, then the blob (vertices, indices, texels; header
//! offsets relative to it). Texel rows in Unity storage order (row 0 = v 0); cube faces in D3D
//! layer order.

use serde_json::{json, Value};

pub const MAGIC: [u8; 8] = *b"BSOBJ\0\0\0";
pub const VERSION: u32 = 1;

/// Streams a game mesh lacks are zeros (the obstacle frame and fake glow have no normals: D3D feeds
/// the shader zeros too); tangent.w is the handedness.
pub const VERTEX_STRIDE: usize = 48;

#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub tangent: [f32; 4],
    pub uv: [f32; 2],
}

#[derive(Clone, Debug, PartialEq)]
pub struct MeshRecord {
    pub name: String,
    /// Indices are relative to it.
    pub base_vertex: u32,
    pub vertex_count: u32,
    pub first_index: u32,
    pub index_count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dimension {
    D2,
    Cube,
    D3,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LevelRecord {
    pub offset: u64,
    pub size: u64,
    pub width: u32,
    pub height: u32,
    /// Depth slices (3D) or faces (cube: 6), 1 for 2D.
    pub layers: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextureRecord {
    pub name: String,
    pub format: String,
    pub dimension: Dimension,
    pub levels: Vec<LevelRecord>,
    /// Unity sampler state: filter 0 point / 1 bilinear / 2 trilinear; wrap 0 repeat / 1 clamp / 2
    /// mirror.
    pub filter: u32,
    pub aniso: u32,
    pub wrap_u: u32,
    pub wrap_v: u32,
    pub wrap_w: u32,
    pub source: String,
}

impl TextureRecord {
    pub fn bytes_per_texel(&self) -> u32 {
        if self.format == "r8unorm" {
            1
        } else {
            4
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ObjectAssets {
    pub meshes: Vec<MeshRecord>,
    pub textures: Vec<TextureRecord>,
    /// (offset, length) inside the blob.
    pub vertex_range: (u64, u64),
    pub index_range: (u64, u64),
    pub sources: Value,
}

#[derive(Debug)]
pub struct AssetError(pub String);

impl std::fmt::Display for AssetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "objects asset: {}", self.0)
    }
}

impl std::error::Error for AssetError {}

fn dim_name(d: Dimension) -> &'static str {
    match d {
        Dimension::D2 => "2d",
        Dimension::Cube => "cube",
        Dimension::D3 => "3d",
    }
}

impl ObjectAssets {
    pub fn mesh(&self, name: &str) -> Option<&MeshRecord> {
        self.meshes.iter().find(|m| m.name == name)
    }

    pub fn texture(&self, name: &str) -> Option<&TextureRecord> {
        self.textures.iter().find(|t| t.name == name)
    }

    pub fn read(bytes: &[u8]) -> Result<(ObjectAssets, &[u8]), AssetError> {
        let err = |m: &str| AssetError(m.to_string());
        if bytes.get(0..8) != Some(&MAGIC[..]) {
            return Err(err("not an objects asset file"));
        }
        let u32_at = |at: usize| {
            bytes
                .get(at..at + 4)
                .map(|s| u32::from_le_bytes(s.try_into().unwrap()))
                .ok_or_else(|| err("truncated"))
        };
        let version = u32_at(8)?;
        if version != VERSION {
            return Err(AssetError(format!("version {version}, expected {VERSION}")));
        }
        let len = u32_at(12)? as usize;
        let header = bytes
            .get(16..16 + len)
            .ok_or_else(|| err("truncated header"))?;
        let blob_start = (16 + len + 15) & !15;
        let blob = bytes
            .get(blob_start..)
            .ok_or_else(|| err("truncated blob"))?;
        let h: Value = serde_json::from_slice(header).map_err(|e| AssetError(e.to_string()))?;
        let u = |v: &Value, k: &str| {
            v[k].as_u64()
                .ok_or_else(|| AssetError(format!("missing {k}")))
        };
        let mut meshes = Vec::new();
        for m in h["meshes"].as_array().ok_or_else(|| err("no meshes"))? {
            meshes.push(MeshRecord {
                name: m["name"].as_str().unwrap_or("").to_string(),
                base_vertex: u(m, "baseVertex")? as u32,
                vertex_count: u(m, "vertexCount")? as u32,
                first_index: u(m, "firstIndex")? as u32,
                index_count: u(m, "indexCount")? as u32,
            });
        }
        let mut textures = Vec::new();
        for t in h["textures"].as_array().ok_or_else(|| err("no textures"))? {
            let dimension = match t["dimension"].as_str() {
                Some("cube") => Dimension::Cube,
                Some("3d") => Dimension::D3,
                _ => Dimension::D2,
            };
            let mut levels = Vec::new();
            for l in t["levels"].as_array().ok_or_else(|| err("no levels"))? {
                levels.push(LevelRecord {
                    offset: u(l, "offset")?,
                    size: u(l, "size")?,
                    width: u(l, "width")? as u32,
                    height: u(l, "height")? as u32,
                    layers: u(l, "layers")? as u32,
                });
            }
            for l in &levels {
                if l.offset + l.size > blob.len() as u64 {
                    return Err(err("texture level past the blob"));
                }
            }
            textures.push(TextureRecord {
                name: t["name"].as_str().unwrap_or("").to_string(),
                format: t["format"].as_str().unwrap_or("rgba8unorm").to_string(),
                dimension,
                levels,
                filter: t["filter"].as_u64().unwrap_or(2) as u32,
                aniso: t["aniso"].as_u64().unwrap_or(1) as u32,
                wrap_u: t["wrapU"].as_u64().unwrap_or(0) as u32,
                wrap_v: t["wrapV"].as_u64().unwrap_or(0) as u32,
                wrap_w: t["wrapW"].as_u64().unwrap_or(0) as u32,
                source: t["source"].as_str().unwrap_or("").to_string(),
            });
        }
        let range = |k: &str| -> Result<(u64, u64), AssetError> {
            let a = h[k]
                .as_array()
                .ok_or_else(|| AssetError(format!("missing {k}")))?;
            let r = (
                a.first().and_then(Value::as_u64).unwrap_or(0),
                a.get(1).and_then(Value::as_u64).unwrap_or(0),
            );
            if r.0 + r.1 > blob.len() as u64 {
                return Err(AssetError(format!("{k} past the blob")));
            }
            Ok(r)
        };
        let assets = ObjectAssets {
            meshes,
            textures,
            vertex_range: range("vertices")?,
            index_range: range("indices")?,
            sources: h["sources"].clone(),
        };
        Ok((assets, blob))
    }
}

#[derive(Default)]
pub struct AssetWriter {
    vertices: Vec<Vertex>,
    indices: Vec<u16>,
    meshes: Vec<MeshRecord>,
    texels: Vec<u8>,
    textures: Vec<TextureRecord>,
    pub sources: serde_json::Map<String, Value>,
}

impl AssetWriter {
    pub fn mesh(&mut self, name: &str, vertices: &[Vertex], indices: &[u32]) {
        assert!(
            vertices.len() <= u16::MAX as usize,
            "{name}: too many vertices for u16 indices"
        );
        self.meshes.push(MeshRecord {
            name: name.to_string(),
            base_vertex: self.vertices.len() as u32,
            vertex_count: vertices.len() as u32,
            first_index: self.indices.len() as u32,
            index_count: indices.len() as u32,
        });
        self.vertices.extend_from_slice(vertices);
        self.indices.extend(indices.iter().map(|&i| i as u16));
    }

    /// `levels`: (width, height, layers, bytes) per level, level 0 first.
    #[allow(clippy::too_many_arguments)]
    pub fn texture(
        &mut self,
        name: &str,
        format: &str,
        dimension: Dimension,
        levels: Vec<(u32, u32, u32, Vec<u8>)>,
        filter: u32,
        aniso: u32,
        wrap: [u32; 3],
        source: &str,
    ) {
        let mut recs = Vec::new();
        for (width, height, layers, bytes) in levels {
            while !self.texels.len().is_multiple_of(16) {
                self.texels.push(0);
            }
            recs.push(LevelRecord {
                offset: self.texels.len() as u64,
                size: bytes.len() as u64,
                width,
                height,
                layers,
            });
            self.texels.extend_from_slice(&bytes);
        }
        self.textures.push(TextureRecord {
            name: name.to_string(),
            format: format.to_string(),
            dimension,
            levels: recs,
            filter,
            aniso,
            wrap_u: wrap[0],
            wrap_v: wrap[1],
            wrap_w: wrap[2],
            source: source.to_string(),
        });
    }

    pub fn finish(mut self) -> Vec<u8> {
        // blob: vertices | indices (padded to 16) | texels
        let vbytes: &[u8] = bytemuck::cast_slice(&self.vertices);
        let mut blob =
            Vec::with_capacity(vbytes.len() + self.indices.len() * 2 + self.texels.len() + 64);
        blob.extend_from_slice(vbytes);
        let vertices = (0u64, vbytes.len() as u64);
        let istart = blob.len() as u64;
        blob.extend_from_slice(bytemuck::cast_slice(&self.indices));
        let indices = (istart, (self.indices.len() * 2) as u64);
        while blob.len() % 16 != 0 {
            blob.push(0);
        }
        let tstart = blob.len() as u64;
        blob.extend_from_slice(&self.texels);
        for t in &mut self.textures {
            for l in &mut t.levels {
                l.offset += tstart;
            }
        }
        let header = json!({
            "meshes": self.meshes.iter().map(|m| json!({
                "name": m.name, "baseVertex": m.base_vertex, "vertexCount": m.vertex_count,
                "firstIndex": m.first_index, "indexCount": m.index_count,
            })).collect::<Vec<_>>(),
            "textures": self.textures.iter().map(|t| json!({
                "name": t.name, "format": t.format, "dimension": dim_name(t.dimension),
                "levels": t.levels.iter().map(|l| json!({"offset": l.offset, "size": l.size, "width": l.width, "height": l.height, "layers": l.layers})).collect::<Vec<_>>(),
                "filter": t.filter, "aniso": t.aniso, "wrapU": t.wrap_u, "wrapV": t.wrap_v, "wrapW": t.wrap_w, "source": t.source,
            })).collect::<Vec<_>>(),
            "vertices": [vertices.0, vertices.1],
            "indices": [indices.0, indices.1],
            "sources": Value::Object(self.sources),
        });
        let header = serde_json::to_vec(&header).expect("header json");
        let mut out = Vec::with_capacity(16 + header.len() + 16 + blob.len());
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&(header.len() as u32).to_le_bytes());
        out.extend_from_slice(&header);
        while out.len() % 16 != 0 {
            out.push(0);
        }
        out.extend_from_slice(&blob);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut w = AssetWriter::default();
        let v = [
            Vertex {
                position: [1.0, 2.0, 3.0],
                ..Default::default()
            },
            Vertex::default(),
            Vertex::default(),
        ];
        w.mesh("tri", &v, &[0, 1, 2]);
        w.texture(
            "t",
            "r8unorm",
            Dimension::D3,
            vec![(2, 2, 2, vec![1, 2, 3, 4, 5, 6, 7, 8])],
            1,
            1,
            [0, 0, 0],
            "test",
        );
        w.texture(
            "c",
            "rgba8unorm-srgb",
            Dimension::Cube,
            vec![(1, 1, 6, vec![9; 24])],
            2,
            1,
            [1, 1, 1],
            "test",
        );
        let bytes = w.finish();
        let (a, blob) = ObjectAssets::read(&bytes).unwrap();
        let m = a.mesh("tri").unwrap();
        assert_eq!(
            (m.base_vertex, m.vertex_count, m.first_index, m.index_count),
            (0, 3, 0, 3)
        );
        let vb = &blob[a.vertex_range.0 as usize..(a.vertex_range.0 + a.vertex_range.1) as usize];
        assert_eq!(
            bytemuck::pod_read_unaligned::<Vertex>(&vb[..VERTEX_STRIDE]).position,
            [1.0, 2.0, 3.0]
        );
        let ib = &blob[a.index_range.0 as usize..(a.index_range.0 + a.index_range.1) as usize];
        assert_eq!(
            ib.chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect::<Vec<_>>(),
            vec![0, 1, 2]
        );
        let t = a.texture("t").unwrap();
        assert_eq!(t.dimension, Dimension::D3);
        let l = &t.levels[0];
        assert_eq!(
            &blob[l.offset as usize..(l.offset + l.size) as usize],
            &[1, 2, 3, 4, 5, 6, 7, 8]
        );
        let c = a.texture("c").unwrap();
        assert_eq!(
            (c.dimension, c.levels[0].layers, c.wrap_u),
            (Dimension::Cube, 6, 1)
        );
    }
}
